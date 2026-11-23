// Regenerates the error catalogue's outputs in `@finisher/contracts` (arch D51, #323) from
// fin-errors' rows (`cargo run -p fin-errors --example export_catalogue`):
// - `errors.json`: the export as it prints it (`{version, codes: [{code, class, feature,
//   retired?, details}], $defs}`, sorted by code); each code's details schema is what #202's
//   message catalogue checks its placeholders against;
// - `src/generated/errors.ts`: `ErrorClass`, `ERROR_CLASS` (code -> class), `ErrorCode`, the
//   `ErrorDetails` interface keyed by code (json-schema-to-typescript), and the Effect schema of
//   each named details type (`src/codegen/effect.ts`, as `generate.mjs` writes `schemas.ts`).
// `--out <dir>` writes both under <dir> instead of the contracts package, for the drift gate
// (`scripts/check-generated-types.mjs`). Deterministic: no timestamps, fixed banner. Needs no network.
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "json-schema-to-typescript";
import { effectSchemas } from "../src/codegen/effect.ts";
import { forTypeScript } from "../src/codegen/jstt-input.ts";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(pkg, "../..");
const i = process.argv.indexOf("--out");
const out = i === -1 ? join(repo, "packages/contracts") : resolve(process.argv[i + 1]);

const cargo = spawnSync("cargo", ["run", "-q", "-p", "fin-errors", "--example", "export_catalogue"], {
  cwd: repo,
  encoding: "utf8",
  maxBuffer: 64 * 1024 * 1024,
});
if (cargo.status !== 0) {
  process.stderr.write(cargo.stderr);
  process.exit(cargo.status ?? 1);
}
const doc = JSON.parse(cargo.stdout);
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

const lines = [banner, ""];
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
const names = Object.keys(defs).sort();
if (names.length > 0) {
  // The Effect schemas of the named details types, each checked against its type above.
  const effect = effectSchemas(doc, {
    roots: names,
    opaque: [],
    typesModule: "./errors.ts",
    typesSource: types,
    banner: "",
  });
  lines.push(effect.trim());
}

const generated = join(out, "src/generated");
mkdirSync(generated, { recursive: true });
writeFileSync(join(out, "errors.json"), cargo.stdout);
writeFileSync(join(generated, "errors.ts"), `${lines.join("\n")}\n`);
