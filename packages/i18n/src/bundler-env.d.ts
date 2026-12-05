/** The bundler's glob import (Vite, and vitest with it): the files that match, by path, read at build time. */
interface ImportMeta {
  readonly url: string;
  glob(pattern: string, options: { eager: true; import: "default" }): Record<string, unknown>;
  glob(pattern: string, options: { import: "default" }): Record<string, () => Promise<unknown>>;
}
