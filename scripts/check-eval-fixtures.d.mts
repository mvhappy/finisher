// Types of `check-eval-fixtures.mjs` for the TypeScript that reuses its manifest check.
export const MANIFEST: string;
export function checkManifest(manifest: unknown, options?: { today?: string; allowLoopback?: boolean }): string[];
export function checkEvalFixtures(root: string, options?: { today?: string; allowLoopback?: boolean }): string[];
