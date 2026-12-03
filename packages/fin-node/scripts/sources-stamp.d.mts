// Types of sources-stamp.mjs (#1103), for the tests that drive it.
import type { GitRunner } from "../source-stamp.js";

export interface Sources {
  readonly fp: { readonly fingerprint: string; readonly dirty: boolean };
  readonly commit: string | null;
}
export const REPO: string;
export const PENDING: string;
export function sourcesNow(repo?: string, git?: GitRunner): Sources | null;
export function writeSourcesStamp(dir: string, sources: Sources | null): string | null;
export function capturePending(dir: string, sources?: Sources | null): Sources | null;
export function commitPending(dir: string): string | null;
