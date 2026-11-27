// Types of scripts/bundle-native-plugins.mjs for the finisherd tests (TypeScript).
/** A Node `process.platform`/`process.arch` pair as manifests name it, or undefined. */
export function platformOf(platform?: string, arch?: string): string | undefined;
/** Assembles `bundled` into `out` for `platform` with `exec`; returns the package names. */
export function assemble(o: { bundled: string; out: string; exec?: string; platform: string }): string[];
export const EXECUTABLE: string;
