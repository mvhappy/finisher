/** `(args, input?) => stdout`, or null when git fails. */
export type GitRunner = (args: string[], input?: string) => string | null;
export interface SourceFingerprint {
  fingerprint: string;
  dirty: boolean;
}
export declare const SOURCES_STAMP: string;
export declare const RUST_INPUTS: string[];
/** A git runner for `repo` (git's location variables dropped from `env`). */
export declare function gitIn(repo: string, spawn?: unknown, env?: NodeJS.ProcessEnv): GitRunner;
/** The Rust-source fingerprint, or null when git fails or HEAD has no `crates`. */
export declare function sourceFingerprint(git: GitRunner): SourceFingerprint | null;
export declare function stampJson(fp: SourceFingerprint, commit: string | null, builtAt?: string): string;
export declare function headCommit(git: GitRunner): string | null;
/** Throws when the binary in `dir` has no stamp or one of other sources; otherwise returns why it passed. */
export declare function checkNativeSources(opts: {
  dir: string;
  repo: string;
  env?: Record<string, string | undefined>;
  exists: (path: string) => boolean;
  readFile: (path: string) => string;
  git?: () => GitRunner;
}): "allowed" | "no checkout" | "no git" | "fresh";
