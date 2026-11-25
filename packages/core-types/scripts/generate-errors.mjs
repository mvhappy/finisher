// Regenerates the error catalogue's outputs in `@finisher/contracts` (arch D51, #323) from
// fin-errors' rows (`cargo run -p fin-errors --example export_catalogue`):
// - `errors.json`: the export as it prints it (`{version, codes: [{code, class, feature,
//   retired?, details}], $defs}`, sorted by code); each code's details schema is what #202's
//   message catalogue checks its placeholders against;
// - `src/generated/errors.ts`: `ErrorClass`, `ERROR_CLASS` (code -> class), `ErrorCode`, the
//   `ErrorDetails` interface keyed by code (json-schema-to-typescript), and the Effect schema of
//   each named details type (`src/codegen/effect.ts`, as `generate.mjs` writes `schemas.ts`), and
//   `ERROR_DETAILS_SCHEMA` (each typed code's schema, by code).
// The Effect schemas live in `errors.ts` beside the types they are checked against, so they
// name those types directly; their one import goes at the top of the file.
// `--out <dir>` writes both under <dir> instead of the contracts package, for the drift gate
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

const lines = [banner, ""];
if (effect !== undefined) lines.push(EFFECT_IMPORT, "");
for (const c of doc.codes) {
  if (!CLASSES.includes(c.class)) throw new Error(`${c.code}: unknown class ${c.class}`);
}
lines.push(`export type ErrorClass = ${CLASSES.map((c) => JSON.stringify(c)).join(" | ")};`, "");
lines.push("/** Each code's class (its catalogue row): what a caller does about it, and `fin`'s exit. */");
lines.push("export const ERROR_CLASS = {");
for (const c of doc.codes) lines.push(`  ${c.code}: ${JSON.stringify(c.class)},`);
lines.push("} as const satisfies Record<string, ErrorClass>;", "");
lines.push("/** Every code of the catalogue. */");
lines.push("export type ErrorCode = keyof typeof ERROR_CLASS;", "");
lines.push(types.trim());
if (effect !== undefined) lines.push("", effect.trim());

// Each typed code's Effect schema, by code (`detailsOf`, the strict writer check); a code whose
// details are `Open` (an inline any-object schema, not a named type) has none.
const byCode = doc.codes.flatMap((c) => {
  const ref = typeof c.details?.$ref === "string" ? /^#\/\$defs\/(\w+)$/.exec(c.details.$ref) : null;
  return ref === null ? [] : [[c.code, `${ref[1]}Schema`]];
});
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
