/** The little of Node that the tests use: this package is typed for any runtime (no Node or DOM types). */
declare class URL {
  constructor(input: string, base: string);
}

declare module "node:fs" {
  export function readdirSync(path: URL): string[];
}
