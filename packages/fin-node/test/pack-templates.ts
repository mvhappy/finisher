// The `@finisher/formats` pack's templates for tests (P0 Task 9: the binding serves none, the
// kernel compiles in none): the bundled pack's own file, as the install reads it.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { FormatTemplate } from "@finisher/core-types";

const DIR = fileURLToPath(new URL("../../../resources/plugins/bundled/formats/templates/", import.meta.url));

/** The pack's template `name` (bare), or `null` when the pack has none by that name. */
export function packTemplate(name: string): FormatTemplate | null {
  if (!/^[a-z0-9][a-z0-9-]*$/.test(name)) return null;
  try {
    return JSON.parse(readFileSync(`${DIR}${name}.json`, "utf8")) as FormatTemplate;
  } catch {
    return null;
  }
}
