// Types for output-conventions.mjs (read by packages/contracts' output-conventions test).
export type ConventionException = { rule: string; key: string; scope?: "fin" | "rpc"; reason?: string };
export function conventions(outputs: Record<string, unknown>, opts?: { fin?: boolean; exceptions?: ReadonlyArray<ConventionException> }): string[];
export function exceptionsAdded(before: string | undefined, after: string | undefined): string[];
