// Types of scripts/bundle-native-plugins.mjs for the finisherd tests (TypeScript).
/** A Node `process.platform`/`process.arch` pair as manifests name it, or undefined. */
export function platformOf(platform?: string, arch?: string): string | undefined;
/** Assembles `bundled` into `out` for `platform` with `exec`; returns the package names. */
export function assemble(o: { bundled: string; out: string; exec?: string; platform: string; hostPrompts?: string; hostRoles?: string }): string[];
/** Throws when two prompts, or two roles, that come with the app (the host's files and the bundled packs') share a local name. */
export function checkBundleNames(bundled: string, hosts?: { prompts?: string; roles?: string }): void;
export const EXECUTABLE: string;
