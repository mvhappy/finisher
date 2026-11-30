// The error catalogue's generator (`packages/core-types/scripts/generate-errors.mjs`, arch D51,
// #323) on a typed row: every code is `Open` today, so the Effect-schema path runs only here. The
// output keeps its imports at the top, never imports itself, and typechecks under the contracts
// package's compiler options with a consumer of its types and schemas.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync, realpathSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";

const repo = resolve(import.meta.dirname, "..");
const generator = join(repo, "packages/core-types/scripts/generate-errors.mjs");
const contracts = join(repo, "packages/contracts");
const tsc = join(createRequire(import.meta.url).resolve("typescript/package.json"), "..", "bin", "tsc");

// What `fin_errors::catalogue_of` exports for one `Open` row and one typed row.
const exported = {
  $defs: {
    SampleDetails: {
      additionalProperties: false,
      properties: {
        atFrame: { format: "uint32", minimum: 0, type: "integer" },
        reason: { type: "string" },
      },
      required: ["reason", "atFrame"],
      title: "SampleDetails",
      type: "object",
    },
  },
  codes: [
    { class: "conflict", code: "CONFLICT", details: { additionalProperties: true, type: "object" }, feature: "core" },
    { class: "validation", code: "SAMPLE_REFUSED", details: { $ref: "#/$defs/SampleDetails" }, feature: "core" },
  ],
  version: 1,
};

const consumer = `import { ERROR_CLASS, ERROR_DETAILS_SCHEMA, SampleDetailsSchema, type ErrorCode, type ErrorDetails, type SampleDetails } from "./out/src/generated/errors.ts";
const code: ErrorCode = "SAMPLE_REFUSED";
const details: ErrorDetails["SAMPLE_REFUSED"] = { reason: "tooShort", atFrame: 3 };
const same: SampleDetails = details;
const open: ErrorDetails["CONFLICT"] = { anything: [1, 2] };
const bySchema: typeof SampleDetailsSchema = ERROR_DETAILS_SCHEMA.SAMPLE_REFUSED;
export const used = [ERROR_CLASS[code], SampleDetailsSchema, same, open, bySchema];
`;

test("a typed details row generates valid TypeScript: imports first, no self-import, typechecked", (t) => {
  // Its long form: from a hosted runner's 8.3 TEMP (`RUNNER~1`) tsc did not find `effect`
  // through the junction below (#228).
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-generate-errors-")));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "export.json"), `${JSON.stringify(exported, null, 2)}\n`);
  const gen = spawnSync(process.execPath, [generator, "--export", join(dir, "export.json"), "--out", join(dir, "out")], { encoding: "utf8" });
  assert.equal(gen.status, 0, gen.stderr);
  assert.equal(readFileSync(join(dir, "out/errors.json"), "utf8"), readFileSync(join(dir, "export.json"), "utf8"));

  const ts = readFileSync(join(dir, "out/src/generated/errors.ts"), "utf8");
  assert.doesNotMatch(ts, /from "\.\/errors(\.ts)?"/, "no self-import");
  const code = ts.split("\n").filter((l) => l.trim() && !/^\s*(\/\*|\*)/.test(l));
  const imports = code.flatMap((l, i) => (/^import\b/.test(l) ? [i] : []));
  assert.ok(imports.length > 0, "the Effect schemas import Schema");
  assert.deepEqual(imports, imports.map((_, i) => i), `imports first:\n${ts}`);
  assert.match(ts, /export const SampleDetailsSchema = /);
  assert.match(ts, /export const sampleDetailsMatches: Same<typeof SampleDetailsSchema\.Type, SampleDetails> = true;/);
  // Each typed code's schema by code (#323 Task 3: `detailsOf`, the strict writer check); an
  // `Open` code has none.
  assert.match(ts, /export const ERROR_DETAILS_SCHEMA = \{\n {2}SAMPLE_REFUSED: SampleDetailsSchema,\n\}/);
  assert.doesNotMatch(ts, /CONFLICT: \w+Schema/);
  // The class table alone, with no import (#323 Task 3b: the preview reads it without Effect).
  const table = readFileSync(join(dir, "out/src/generated/error-class.ts"), "utf8");
  assert.doesNotMatch(table, /^import\b/m, "error-class.ts imports nothing");
  assert.match(table, /export const ERROR_CLASS = \{\n {2}CONFLICT: "conflict",\n {2}SAMPLE_REFUSED: "\w+",\n\}/);
  assert.match(ts, /export \{ ERROR_CLASS, type ErrorClass, type ErrorCode \} from "\.\/error-class\.ts";/);
  // The preview's copy (its browser build takes relative imports only), beside the contracts package.
  assert.equal(readFileSync(join(dir, "preview/src/generated/error-class.ts"), "utf8"), table);

  // Under the contracts package's options (an ES module package), resolving `effect` from its
  // node_modules.
  symlinkSync(join(contracts, "node_modules"), join(dir, "node_modules"), "junction");
  writeFileSync(join(dir, "package.json"), '{"type": "module"}\n');
  writeFileSync(join(dir, "consumer.ts"), consumer);
  const tsconfig = { extends: join(contracts, "tsconfig.json"), compilerOptions: { types: [] }, include: ["consumer.ts", "out/src/generated/errors.ts"] };
  writeFileSync(join(dir, "tsconfig.json"), JSON.stringify(tsconfig));
  const check = spawnSync(process.execPath, [tsc, "--noEmit", "-p", dir], { encoding: "utf8" });
  assert.equal(check.status, 0, `${check.stdout}${check.stderr}\n${ts}`);
});
