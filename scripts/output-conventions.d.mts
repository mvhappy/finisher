// Types for output-conventions.mjs (read by packages/contracts' output-conventions test).
/** `at`: the output ids (`fin` command ids, `rpc:<method>`, `stream:<method>`) or `"<id> <path>"` it holds for. */
export type ConventionException = { rule: string; key: string; at: ReadonlyArray<string>; reason?: string };
export function conventions(outputs: Record<string, unknown>, opts?: { fin?: boolean | ((id: string) => boolean); exceptions?: ReadonlyArray<ConventionException>; openObjects?: boolean | ((id: string) => boolean) }): string[];
export function exceptionsAdded(before: string | undefined, after: string | undefined): string[];
/** Keys whose value may be an object of any shape (OUTPUT_OPEN_OBJECT). */
export const OPEN_OBJECT_KEYS: ReadonlySet<string>;
