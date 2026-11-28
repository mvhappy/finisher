// Types of `fixture-fonts.mjs` for the runner, which resolves a task's fonts with it.
export interface CatalogFile {
  readonly sha256: string;
  readonly size: number;
  readonly urls: readonly string[];
}
export const CATALOG: string;
export function readCatalog(path?: string): unknown;
export function fontPath(cacheDir: string, sha256: string): string;
export function catalogFiles(catalog: unknown, entry: string): CatalogFile[];
