import { Schema } from "effect";

/**
 * Every error everywhere is `{ code, message, details, fix?, class? }` (spec §19). `code` stays an open
 * string: a code this reader does not know (a newer server's, a plugin's) decodes and is treated
 * as `internal` (arch D39, #323); it is never closed to the catalogue's `ErrorCode` union (a
 * plain `string`, not `ErrorCode | (string & {})`, so `e.code === "X"` narrows it). `details`
 * stays `unknown` on the wire: `detailsOf(e, code)` narrows it to the code's catalogue type.
 * `class` is stamped by the server from its catalogue row (#323 Task 3b): a reader uses it only
 * for a code it does not know (`classOf(code, e.class)`), so it stays an open string here too.
 */
export class FinError extends Schema.TaggedError<FinError>()("FinError", {
  code: Schema.String,
  message: Schema.String,
  details: Schema.Unknown,
  fix: Schema.optional(Schema.String),
  class: Schema.optional(Schema.String),
}) {}
