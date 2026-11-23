// The error catalogue's helpers (arch D51, #323) over the generated `generated/errors.ts` (from
// fin-errors' rows, `packages/core-types/scripts/generate-errors.mjs`): a code's class and
// `fin`'s exit code for it (arch §9 item 7). A code the catalogue does not list is `internal`.
import { ERROR_CLASS, type ErrorClass, type ErrorCode } from "./generated/errors.ts";

export { ERROR_CLASS, type ErrorClass, type ErrorCode, type ErrorDetails } from "./generated/errors.ts";

/** `fin`'s exit code of each class (`crates/fin-errors/src/class.rs` `Class::exit`). */
export const EXIT = { ok: 0, usage: 2, validation: 3, conflict: 4, unavailable: 5, internal: 6, denied: 7, pending: 8 } as const;

/** Whether `code` is a code of the catalogue (an own key: never an `Object.prototype` name). */
export function isKnownCode(code: string): code is ErrorCode {
  return Object.hasOwn(ERROR_CLASS, code);
}

/** The class of `code`: its row's, else `internal`. */
export function classOf(code: string): ErrorClass {
  return isKnownCode(code) ? ERROR_CLASS[code] : "internal";
}

/** The exit code `fin` (and the console) exits with for `code`. */
export function exitCodeOf(code: string): number {
  return EXIT[classOf(code)];
}
