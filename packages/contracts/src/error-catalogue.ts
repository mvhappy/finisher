// The error catalogue's helpers (arch D51, #323) over the generated `generated/errors.ts` (from
// fin-errors' rows, `packages/core-types/scripts/generate-errors.mjs`): a code's class and
// `fin`'s exit code for it (arch §9 item 7). A code the catalogue does not list takes the class
// the server stamped on the wire (#323 Task 3b), else is `internal`.
// Typed details (#323 Task 3): writers are strict (`checkDetails`: a field the code does not
// declare is refused, checked in tests only), readers are tolerant (`detailsOf`: a field they do
// not know is ignored).
import { Exit, Schema } from "effect";
import { ERROR_CLASS, ERROR_DETAILS_SCHEMA, type ErrorClass, type ErrorCode, type ErrorDetails } from "./generated/errors.ts";

export { type CustomiseLayer, ERROR_CLASS, type ErrorClass, type ErrorCode, type ErrorDetails, type PluginNotEnabledBy } from "./generated/errors.ts";

/** `fin`'s exit code of each class (`crates/fin-errors/src/class.rs` `Class::exit`). */
export const EXIT = { ok: 0, usage: 2, validation: 3, conflict: 4, unavailable: 5, internal: 6, denied: 7, pending: 8 } as const;

/** Whether `code` is a code of the catalogue (an own key: never an `Object.prototype` name). */
export function isKnownCode(code: string): code is ErrorCode {
  return Object.hasOwn(ERROR_CLASS, code);
}

/** Whether `value` names a class (an own key of `EXIT` other than `ok`). */
function isClass(value: unknown): value is ErrorClass {
  return typeof value === "string" && value !== "ok" && Object.hasOwn(EXIT, value);
}

/**
 * The class of `code` (#323 Task 3b): this reader's own row wins; a code it does not know takes
 * `wireClass` (the `class` the server stamped); an unknown class value, or none, is `internal`.
 */
export function classOf(code: string, wireClass?: unknown): ErrorClass {
  if (isKnownCode(code)) return ERROR_CLASS[code];
  return isClass(wireClass) ? wireClass : "internal";
}

/** The exit code `fin` (and the console) exits with for `code`, by `classOf(code, wireClass)`. */
export function exitCodeOf(code: string, wireClass?: unknown): number {
  return EXIT[classOf(code, wireClass)];
}

/**
 * A raise site's arguments after the message for `C`: its details, optional only where the
 * code's schema admits `{}` (every untyped code), then the fix.
 */
export type DetailsArgs<C extends ErrorCode> = {} extends ErrorDetails[C]
  ? [details?: ErrorDetails[C] | undefined, fix?: string | undefined]
  : [details: ErrorDetails[C], fix?: string | undefined];

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The Effect schema of a typed code's details; `undefined` for an untyped or unknown code. */
function schemaOf(code: string): Schema.Codec<unknown> | undefined {
  return Object.hasOwn(ERROR_DETAILS_SCHEMA, code) ? (ERROR_DETAILS_SCHEMA as Record<string, Schema.Codec<unknown>>)[code] : undefined;
}

/**
 * The details of `e` typed as `code`'s, when `e` is that code and its details decode (a field
 * the reader does not know is ignored); else `undefined`. An untyped code's details are any object.
 */
export function detailsOf<C extends ErrorCode>(e: { readonly code: string; readonly details?: unknown }, code: C): ErrorDetails[C] | undefined {
  if (e.code !== code) return undefined;
  const schema = schemaOf(code);
  if (schema === undefined) return isObject(e.details) ? (e.details as ErrorDetails[C]) : undefined;
  const decoded = Schema.decodeUnknownExit(schema)(e.details);
  return Exit.isSuccess(decoded) ? (decoded.value as ErrorDetails[C]) : undefined;
}

/**
 * Why `details` are not what a writer of `code` may send (a field the code does not declare,
 * a missing or mistyped one, or anything but an object), else `undefined`. A code the catalogue
 * does not list is not checked. Tests and the server's strict mode only: production never
 * rewrites an error (#323).
 */
export function checkDetails(code: string, details: unknown): string | undefined {
  if (!isKnownCode(code)) return undefined;
  const schema = schemaOf(code);
  if (schema === undefined) return isObject(details) ? undefined : "details must be a JSON object";
  const decoded = Schema.decodeUnknownExit(schema, { onExcessProperty: "error" })(details);
  if (Exit.isSuccess(decoded)) return undefined;
  const failure = Exit.findErrorOption(decoded);
  return failure._tag === "Some" ? String(failure.value.message) : "details do not match the code's schema";
}
