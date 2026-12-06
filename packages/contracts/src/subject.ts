// The person a principal is (arch D53). Its own module: the schema needs `effect`, and the
// predicates that ask who a principal is (`principal-is.ts`) are loaded by the page, which may not.
import { Schema } from "effect";

/**
 * The person a principal is, as an opaque id (D53): 1–64 characters of `[a-z0-9_-]`, starting
 * with a letter or a digit, so that it is a plain path part. Only person principals carry one
 * (`local`, `console`, `device`); an agent, MCP or plugin principal is not a person.
 */
export const SubjectIdSchema = Schema.String.check(Schema.isPattern(/^[a-z0-9][a-z0-9_-]{0,63}$/));
export type SubjectId = typeof SubjectIdSchema.Type;
