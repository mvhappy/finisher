import { test } from "node:test";
import assert from "node:assert/strict";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const generator = `
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const out = process.argv[process.argv.indexOf("--out") + 1];
mkdirSync(join(out, "schema"), { recursive: true });
mkdirSync(join(out, "src/generated"), { recursive: true });
writeFileSync(join(out, "schema/fin-core.schema.json"), "{}\\n");
writeFileSync(join(out, "src/generated/index.ts"), "export type A = 1;\\n");
mkdirSync(join(out, "../contracts/src/generated"), { recursive: true });
writeFileSync(join(out, "../contracts/src/generated/schemas.ts"), "export const ASchema = 1;\\n");
mkdirSync(join(out, "../plugin-sdk/src/generated"), { recursive: true });
writeFileSync(join(out, "../plugin-sdk/src/generated/model.ts"), "export const MODEL_FLOOR = 1;\\n");
`;
// The eval harness's generator (sp7h Task 1): `eval-types.ts` from the Rust types of fin-eval.
const evalGenerator = `
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const out = process.argv[process.argv.indexOf("--out") + 1];
mkdirSync(join(out, "src/generated"), { recursive: true });
writeFileSync(join(out, "src/generated/eval-types.ts"), "export type EvalTask = 1;\\n");
`;
// The error catalogue's generator (arch D51, #323): `errors.json`, `generated/errors.ts` and
// `generated/error-class.ts` (#323 Task 3b) in contracts, and that table's copy in the preview.
const errorsGenerator = `
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const out = process.argv[process.argv.indexOf("--out") + 1];
mkdirSync(join(out, "src/generated"), { recursive: true });
writeFileSync(join(out, "errors.json"), '{"version":1}\\n');
writeFileSync(join(out, "src/generated/errors.ts"), "export type ErrorCode = \\"CONFLICT\\";\\n");
writeFileSync(join(out, "src/generated/error-class.ts"), "export const ERROR_CLASS = {};\\n");
mkdirSync(join(out, "../preview/src/generated"), { recursive: true });
writeFileSync(join(out, "../preview/src/generated/error-class.ts"), "export const ERROR_CLASS = {};\\n");
`;
// The message keys' generator (sp9 Task 3): `keys.ts` and `source.ts` from the English catalogue of packages/i18n.
const KEYS_TS = 'export interface Messages {}\n';
const SOURCE_TS = "export const SOURCE_MESSAGES = {};\n";
const keysGenerator = `
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const out = process.argv[process.argv.indexOf("--out") + 1];
mkdirSync(join(out, "src/generated"), { recursive: true });
writeFileSync(join(out, "src/generated/keys.ts"), "export interface Messages {}\\n");
writeFileSync(join(out, "src/generated/source.ts"), "export const SOURCE_MESSAGES = {};\\n");
`;
// The contracts' page-safe files (sp9 Task 5): six files under packages/contracts/src/page/generated.
const PAGE = ["rpc", "rules", "kinds", "client-context", "error-details", "kept-answers"].map((name) => `packages/contracts/src/page/generated/${name}.ts`);
const PAGE_TS = "export const PAGE = 1;\n";
const pageGenerator = `
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const out = process.argv[process.argv.indexOf("--out") + 1];
mkdirSync(join(out, "src/page/generated"), { recursive: true });
for (const name of ["rpc", "rules", "kinds", "client-context", "error-details", "kept-answers"]) writeFileSync(join(out, "src/page/generated", name + ".ts"), "export const PAGE = 1;\\n");
`;
const ERRORS_JSON = '{"version":1}\n';
const ERRORS_TS = 'export type ErrorCode = "CONFLICT";\n';
const ERRORS_CLASS = "export const ERROR_CLASS = {};\n";
const files = (ts, effect = "export const ASchema = 1;\n", evalTs = "export type EvalTask = 1;\n", errors = { json: ERRORS_JSON, ts: ERRORS_TS, cls: ERRORS_CLASS }, sdkModel = "export const MODEL_FLOOR = 1;\n", keys = KEYS_TS, source = SOURCE_TS, page = {}) => ({
  "packages/contracts/scripts/generate-page.mjs": pageGenerator,
  ...Object.fromEntries(PAGE.filter((path) => page[path] !== null).map((path) => [path, page[path] ?? PAGE_TS])),
  "packages/i18n/scripts/generate.mjs": keysGenerator,
  ...(keys === null ? {} : { "packages/i18n/src/generated/keys.ts": keys }),
  ...(source === null ? {} : { "packages/i18n/src/generated/source.ts": source }),
  "packages/core-types/scripts/generate-errors.mjs": errorsGenerator,
  ...(errors.json === null ? {} : { "packages/contracts/errors.json": errors.json }),
  ...(errors.ts === null ? {} : { "packages/contracts/src/generated/errors.ts": errors.ts }),
  ...(errors.cls === null ? {} : { "packages/contracts/src/generated/error-class.ts": errors.cls ?? ERRORS_CLASS }),
  ...(errors.previewCls === null ? {} : { "packages/preview/src/generated/error-class.ts": errors.previewCls ?? ERRORS_CLASS }),
  "packages/eval/scripts/generate.mjs": evalGenerator,
  ...(evalTs === null ? {} : { "packages/eval/src/generated/eval-types.ts": evalTs }),
  "packages/core-types/scripts/generate.mjs": generator,
  "packages/core-types/schema/fin-core.schema.json": "{}\n",
  "packages/core-types/src/generated/index.ts": ts,
  "packages/contracts/src/generated/schemas.ts": effect,
  "packages/plugin-sdk/src/generated/model.ts": sdkModel,
});
const gate = (root) => runGate("./check-generated-types.mjs", ["--root", root]);

test("matching generated files pass", () => {
  const r = gate(fixtureRoot(files("export type A = 1;\n")));
  assert.equal(r.code, 0, r.out);
});

test("a hand-edited generated file is drift", () => {
  const r = gate(fixtureRoot(files("export type A = 2;\n")));
  assert.equal(r.code, 1);
  assert.match(r.out, /GENERATED_TYPES_DRIFT: packages\/core-types\/src\/generated\/index\.ts/);
});

test("a stale contracts Effect schema file is drift", () => {
  const r = gate(fixtureRoot(files("export type A = 1;\n", "export const ASchema = 2;\n")));
  assert.equal(r.code, 1);
  assert.match(r.out, /GENERATED_TYPES_DRIFT: packages\/contracts\/src\/generated\/schemas\.ts/);
});

test("a stale plugin SDK model file is drift (#720: its floor is generated)", () => {
  const r = gate(fixtureRoot(files("export type A = 1;\n", undefined, undefined, undefined, "export const MODEL_FLOOR = 2;\n")));
  assert.equal(r.code, 1);
  assert.match(r.out, /GENERATED_TYPES_DRIFT: packages\/plugin-sdk\/src\/generated\/model\.ts/);
});

test("eval_types_generated: the eval harness's types match the Rust output; a hand edit or a missing file is drift", () => {
  const edited = gate(fixtureRoot(files("export type A = 1;\n", undefined, "export type EvalTask = 2;\n")));
  assert.equal(edited.code, 1);
  assert.match(edited.out, /GENERATED_TYPES_DRIFT: packages\/eval\/src\/generated\/eval-types\.ts/);
  const missing = gate(fixtureRoot(files("export type A = 1;\n", undefined, null)));
  assert.equal(missing.code, 1);
  assert.match(missing.out, /GENERATED_TYPES_DRIFT: packages\/eval\/src\/generated\/eval-types\.ts/);
});

test("error_catalogue_generated: a hand edit of errors.json, generated/errors.ts or generated/error-class.ts, or a missing one, is drift", () => {
  const ok = gate(fixtureRoot(files("export type A = 1;\n")));
  assert.equal(ok.code, 0, ok.out);
  for (const [errors, file] of [
    [{ json: '{"version":2}\n', ts: ERRORS_TS }, /GENERATED_TYPES_DRIFT: packages\/contracts\/errors\.json/],
    [{ json: ERRORS_JSON, ts: 'export type ErrorCode = "OTHER";\n' }, /GENERATED_TYPES_DRIFT: packages\/contracts\/src\/generated\/errors\.ts/],
    [{ json: null, ts: ERRORS_TS }, /GENERATED_TYPES_DRIFT: packages\/contracts\/errors\.json/],
    [{ json: ERRORS_JSON, ts: null }, /GENERATED_TYPES_DRIFT: packages\/contracts\/src\/generated\/errors\.ts/],
    [{ json: ERRORS_JSON, ts: ERRORS_TS, cls: "export const ERROR_CLASS = { X: 1 };\n" }, /GENERATED_TYPES_DRIFT: packages\/contracts\/src\/generated\/error-class\.ts/],
    [{ json: ERRORS_JSON, ts: ERRORS_TS, cls: null }, /GENERATED_TYPES_DRIFT: packages\/contracts\/src\/generated\/error-class\.ts/],
    [{ json: ERRORS_JSON, ts: ERRORS_TS, previewCls: "export const ERROR_CLASS = { X: 1 };\n" }, /GENERATED_TYPES_DRIFT: packages\/preview\/src\/generated\/error-class\.ts/],
  ]) {
    const r = gate(fixtureRoot(files("export type A = 1;\n", undefined, undefined, errors)));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, file);
  }
});

test("message_keys_generated: a hand edit of the i18n keys or source messages, or a missing file, is drift", () => {
  for (const keys of ['export interface Messages { "added.by.hand": null }\n', null]) {
    const r = gate(fixtureRoot(files("export type A = 1;\n", undefined, undefined, undefined, undefined, keys)));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /GENERATED_TYPES_DRIFT: packages\/i18n\/src\/generated\/keys\.ts/);
  }
  for (const source of ['export const SOURCE_MESSAGES = { "added.by.hand": "Added" };\n', null]) {
    const r = gate(fixtureRoot(files("export type A = 1;\n", undefined, undefined, undefined, undefined, undefined, source)));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /GENERATED_TYPES_DRIFT: packages\/i18n\/src\/generated\/source\.ts/);
  }
});

test("page_contracts_generated: a hand edit of any page-safe contracts file, or a missing one, is drift", () => {
  for (const path of PAGE) {
    for (const content of ["export const PAGE = 2;\n", null]) {
      const r = gate(fixtureRoot(files("export type A = 1;\n", undefined, undefined, undefined, undefined, undefined, undefined, { [path]: content })));
      assert.equal(r.code, 1, r.out);
      assert.ok(r.out.includes(`GENERATED_TYPES_DRIFT: ${path} differs`), r.out);
    }
  }
});
