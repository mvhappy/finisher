// Regenerates the error catalogue's outputs in `@finisher/contracts` (arch D51, #323) from
// fin-errors' rows (`cargo run -p fin-errors --example export_catalogue`):
// - `errors.json`: the export as it prints it (`{version, codes: [{code, class, feature,
//   retired?, details}], $defs}`, sorted by code); each code's details schema is what #202's
//   message catalogue checks its placeholders against;
// - `src/generated/error-class.ts`: `ErrorClass`, `ERROR_CLASS` (code -> class) and `ErrorCode`
//   alone, with no import, so a reader that loads nothing of Effect (the preview, #323 Task 3b)
//   can still tell a code it knows from one it does not; the same file is written to
//   `packages/preview/src/generated/error-class.ts` too, as the preview's browser build emits
//   relative imports only (no bare specifier reaches a page, `scripts/build-preview.mjs`);
// - `src/generated/errors.ts`: those three re-exported from `error-class.ts`, the
//   `ErrorDetails` interface keyed by code (json-schema-to-typescript), and the Effect schema of
//   each named details type (`src/codegen/effect.ts`, as `generate.mjs` writes `schemas.ts`), and
//   `ERROR_DETAILS_SCHEMA` (each typed code's schema, by code).
// The Effect schemas live in `errors.ts` beside the types they are checked against, so they
// name those types directly; their one import goes at the top of the file.
// `--out <dir>` writes them under <dir> instead of the contracts package, and the preview's copy
// under `<dir>/../preview` (`--preview-out <dir>` names that package's directory), for the drift gate
// (`scripts/check-generated-types.mjs`); `--export <file>` reads the export from <file> instead
// of running cargo (`scripts/generate-errors.test.mjs`). Deterministic: no timestamps, fixed
// banner. Needs no network.
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "json-schema-to-typescript";
import { EFFECT_IMPORT, effectSchemas } from "../src/codegen/effect.ts";
import { forTypeScript } from "../src/codegen/jstt-input.ts";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(pkg, "../..");
const arg = (name) => {
  const i = process.argv.indexOf(name);
  return i === -1 ? undefined : resolve(process.argv[i + 1]);
};
const out = arg("--out") ?? join(repo, "packages/contracts");
// The preview package is `contracts`' sibling, so a `--out <tmp>/contracts` puts its copy at
// `<tmp>/preview`: the drift gate then compares it without touching the real preview package.
const previewOut = arg("--preview-out") ?? join(out, "../preview");

/** The export's JSON text: `--export`'s file, else `export_catalogue`'s output. */
function exportText() {
  const file = arg("--export");
  if (file !== undefined) return readFileSync(file, "utf8");
  const cargo = spawnSync("cargo", ["run", "-q", "-p", "fin-errors", "--example", "export_catalogue"], {
    cwd: repo,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (cargo.status !== 0) {
    process.stderr.write(cargo.stderr);
    process.exit(cargo.status ?? 1);
  }
  return cargo.stdout;
}
const text = exportText();
const doc = JSON.parse(text);
if (doc.version !== 1 || !Array.isArray(doc.codes)) throw new Error("the catalogue export is not version 1");

const CLASSES = ["usage", "validation", "conflict", "unavailable", "internal", "denied", "pending"];
const banner =
  "/* eslint-disable */\n/**\n * Generated from fin-errors' rows (crates/fin-errors/src/codes/) by\n * packages/core-types/scripts/generate-errors.mjs. Do not edit by hand: change the rows and run\n * `pnpm --filter @finisher/core-types generate:errors`.\n */";

// `ErrorDetails`: one property per code, its details schema (an `Open` code's is any object).
const defs = doc.$defs ?? {};
const root = {
  title: "ErrorDetails",
  description: "Each code's details, by code (an untyped code's are any object).",
  type: "object",
  properties: Object.fromEntries(doc.codes.map((c) => [c.code, c.details])),
  required: doc.codes.map((c) => c.code),
  additionalProperties: false,
  $defs: defs,
};
const types = await compile(forTypeScript(root), "ErrorDetails", {
  bannerComment: "",
  unreachableDefinitions: true,
  additionalProperties: false,
  cwd: pkg,
});

const names = Object.keys(defs).sort();
// The Effect schemas of the named details types, each checked against its type in this file.
const effect =
  names.length === 0
    ? undefined
    : effectSchemas(doc, { roots: names, opaque: [], typesModule: null, typesSource: types, banner: "" });

// Each typed code's Effect schema, by code (`detailsOf`, the strict writer check); a code whose
// details are `Open` (an inline any-object schema, not a named type) has none.
const byCode = doc.codes.flatMap((c) => {
  const ref = typeof c.details?.$ref === "string" ? /^#\/\$defs\/(\w+)$/.exec(c.details.$ref) : null;
  return ref === null ? [] : [[c.code, `${ref[1]}Schema`]];
});
for (const c of doc.codes) {
  if (!CLASSES.includes(c.class)) throw new Error(`${c.code}: unknown class ${c.class}`);
}
// The class table alone: no import, so loading it loads nothing of Effect.
const table = [banner, ""];
table.push(`export type ErrorClass = ${CLASSES.map((c) => JSON.stringify(c)).join(" | ")};`, "");
table.push("/** Each code's class (its catalogue row): what a caller does about it, and `fin`'s exit. */");
table.push("export const ERROR_CLASS = {");
for (const c of doc.codes) table.push(`  ${c.code}: ${JSON.stringify(c.class)},`);
table.push("} as const satisfies Record<string, ErrorClass>;", "");
table.push("/** Every code of the catalogue. */");
table.push("export type ErrorCode = keyof typeof ERROR_CLASS;");

const lines = [banner, ""];
if (effect !== undefined) lines.push(EFFECT_IMPORT);
// `ErrorCode` is named here only by an empty `ERROR_DETAILS_SCHEMA` (below).
if (byCode.length === 0) lines.push('import type { ErrorCode } from "./error-class.ts";');
lines.push("");
lines.push('export { ERROR_CLASS, type ErrorClass, type ErrorCode } from "./error-class.ts";', "");
lines.push(types.trim());
if (effect !== undefined) lines.push("", effect.trim());

lines.push("", "/** The Effect schema of each typed code's details, by code; an untyped code has none. */");
if (byCode.length === 0) {
  lines.push("export const ERROR_DETAILS_SCHEMA: { readonly [C in ErrorCode]?: never } = {};");
} else {
  lines.push("export const ERROR_DETAILS_SCHEMA = {");
  for (const [code, schema] of byCode) lines.push(`  ${code}: ${schema},`);
  lines.push("} as const;");
}

const generated = join(out, "src/generated");
mkdirSync(generated, { recursive: true });
writeFileSync(join(out, "errors.json"), text);
writeFileSync(join(generated, "errors.ts"), `${lines.join("\n")}\n`);
writeFileSync(join(generated, "error-class.ts"), `${table.join("\n")}\n`);
const preview = join(previewOut, "src/generated");
mkdirSync(preview, { recursive: true });
writeFileSync(join(preview, "error-class.ts"), `${table.join("\n")}\n`);
