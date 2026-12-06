/**
 * The little of Node that the tests use. This package is typed for the browser
 * (no Node types), and one test reads the tokens stylesheet from disk.
 */
declare module "node:fs" {
  export function readFileSync(path: URL, encoding: "utf8"): string;
}

interface ImportMeta {
  readonly url: string;
}
