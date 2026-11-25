// Types for output-conventions.mjs (read by packages/contracts' output-conventions test).
/** `at`: the places it holds for, each `"<id> <path>"` (the id a `fin` command id, `rpc:<method>` or `stream:<method>`). */
export type ConventionException = { rule: string; key: string; at: ReadonlyArray<string>; reason?: string };
export function conventions(outputs: Record<string, unknown>, opts?: { fin?: boolean | ((id: string) => boolean); exceptions?: ReadonlyArray<ConventionException>; openObjects?: boolean | ((id: string) => boolean); elements?: boolean | ((id: string) => boolean); complete?: boolean }): string[];
export function exceptionsAdded(before: string | undefined, after: string | undefined): string[];
/** Keys whose value may be any object (OUTPUT_OPEN_OBJECT, OUTPUT_UNTYPED), each in an object holding every key of one of its sibling sets. */
export const OPEN_OBJECT_KEYS: ReadonlyMap<string, ReadonlyArray<ReadonlyArray<string>>>;
