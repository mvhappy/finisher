// Types for output-conventions.mjs (read by packages/contracts' output-conventions test).
/** `at`: the places it holds for, each `"<id> <path>"` (the id a `fin` command id, `rpc:<method>` or `stream:<method>`). */
export type ConventionException = { rule: string; key: string; at: ReadonlyArray<string>; reason?: string; approved?: string };
export function conventions(outputs: Record<string, unknown>, opts?: { fin?: boolean | ((id: string) => boolean); exceptions?: ReadonlyArray<ConventionException>; openObjects?: boolean | ((id: string) => boolean); elements?: boolean | ((id: string) => boolean); complete?: boolean; models?: Record<string, unknown> }): string[];
export function exceptionsAdded(before: string | undefined, after: string | undefined, approvals?: ReadonlyMap<string, { readonly places: ReadonlyArray<string> }>): string[];
/** The approved one-time growths of the allow-list, by issue, each with the exact `"<rule> <key> at <id> <path>"` entries it allows. */
export const APPROVALS: ReadonlyMap<string, { readonly why: string; readonly places: ReadonlyArray<string> }>;
/** fin-core's stored and model types an output may reference under `x-stored` (#740), each with why. */
export const STORED_DEFS: ReadonlyMap<string, string>;
/** Stored keys (#771): each name's key and the places (`"<id> <path>"`) it may stand, with why. */
export const STORED_KEYS: ReadonlyMap<string, { readonly key: string; readonly at: ReadonlyArray<string>; readonly why: string }>;
/** Keys whose value may be any object (OUTPUT_OPEN_OBJECT, OUTPUT_UNTYPED), each in an object holding every key of one of its sibling sets. */
export const OPEN_OBJECT_KEYS: ReadonlyMap<string, ReadonlyArray<ReadonlyArray<string>>>;
