// Types of scripts/build-wasm.mjs for the harness's parity specs (TypeScript; 6F Task 21).
export const PARITY_GLUE: string;
export const PARITY_WASM: string;
/** Where the parity build lands (outside `dist/`). */
export function parityDir(root?: string, env?: Record<string, string | undefined>): string;
/** Builds the parity module (`--features parity`) there. */
export function buildParity(o?: { root?: string; env?: Record<string, string | undefined> }): { out: string; size: number };
