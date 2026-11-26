// Types of scripts/fetch-electron-ffmpeg.mjs for the harness's fixtures (TypeScript).
export interface FfmpegAsset {
  release: string;
  asset: string;
  archiveSha256: string;
  library: string;
  librarySha256: string;
  url: string;
}
export function repoRoot(): string;
export function targetRoot(root?: string, env?: NodeJS.ProcessEnv): string;
export function checkoutTarget(root?: string, env?: NodeJS.ProcessEnv): string;
export function sha256Of(bytes: Uint8Array): string;
export function readRecords(root?: string): Record<string, unknown>;
export function assetFor(options?: { records?: Record<string, unknown>; platform?: string; arch?: string }): FfmpegAsset;
export function libraryPath(dist: string, platform?: string, library?: string): string;
export function verifySha256(bytes: Uint8Array, want: string, what: string): void;
export function fetchElectronFfmpeg(options?: { root?: string; env?: NodeJS.ProcessEnv; platform?: string; arch?: string; fetchImpl?: typeof fetch }): Promise<string>;
export function distOf(exe: string, platform?: string): string;
export function copyDist(from: string, to: string): void;
export function swappedElectron(options: { exe: string; root?: string; env?: NodeJS.ProcessEnv; platform?: string; arch?: string }): Promise<string>;
