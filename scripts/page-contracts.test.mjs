// The contracts' page-safe entry (sp9 plan Task 5): what `@finisher/contracts/page` and its
// sub-paths load, held by walking real files from the package's exports; the walk's own rules on
// fixtures; and where the generated files are held against drift. The generator's rules are
// scripts/page-contracts-generate.test.mjs, the page's `mayCall` scripts/page-may-call.test.mjs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { exportedFiles, importGraph } from "./client-imports/graph.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const MANIFEST = "packages/contracts/package.json";
const at = ({ source, from, line }) => `${from}:${line} ${source}`;

test("page_export_import_graph_has_no_effect", () => {
  const entries = exportedFiles(ROOT, MANIFEST, "./page");
  assert.ok(entries.includes("packages/contracts/src/page/index.ts"), "the contracts export ./page");
  const graph = importGraph(ROOT, entries);
  // Nothing outside the repository at all: not effect, not @effect/*, not a Node built-in.
  assert.deepEqual(graph.external.map(at), []);
  assert.deepEqual(graph.missing.map(at), []);
  // The walk skips `import type` statements because the compiler removes them whole.
  assert.equal(JSON.parse(readFileSync(join(ROOT, "tsconfig.base.json"), "utf8")).compilerOptions.verbatimModuleSyntax, true);
});

test("the walk finds effect two files from the entry, with the file and line that name it", () => {
  const root = fixtureRoot({
    "packages/contracts/src/page/index.ts": 'export { A } from "./a.ts";\n',
    "packages/contracts/src/page/a.ts": '// a comment\nimport { b } from "../b.ts";\nexport const A = b;\n',
    "packages/contracts/src/b.ts": 'import { Schema } from "effect";\nexport const b = Schema.String;\n',
  });
  const graph = importGraph(root, ["packages/contracts/src/page/index.ts"]);
  assert.deepEqual(graph.external.map(at), ["packages/contracts/src/b.ts:1 effect"]);
  assert.deepEqual(graph.files, ["packages/contracts/src/b.ts", "packages/contracts/src/page/a.ts", "packages/contracts/src/page/index.ts"]);
});

test("an import type statement is not followed, an import with a type name in it is", () => {
  const effect = 'import { Schema } from "effect";\nexport type T = typeof Schema.String.Type;\n';
  const root = fixtureRoot({
    "src/erased.ts": 'import type { T } from "./a.ts";\nexport type { T as U } from "./a.ts";\nexport type V = import("./a.ts").T;\nexport const x: T | undefined = undefined;\n',
    "src/kept.ts": 'import { type T } from "./a.ts";\nexport const x: T | undefined = undefined;\n',
    "src/a.ts": effect,
  });
  assert.deepEqual(importGraph(root, ["src/erased.ts"]), { files: ["src/erased.ts"], external: [], missing: [] });
  assert.deepEqual(importGraph(root, ["src/kept.ts"]).external.map(at), ["src/a.ts:1 effect"]);
});

test("a re-export, a bare import, a dynamic import and require are followed", () => {
  const root = fixtureRoot({
    "src/index.ts": 'export * from "./a.ts";\nimport "./b.ts";\nexport const c = () => import("./c.ts");\nexport const d = require("./d.ts");\n',
    ...Object.fromEntries(["a", "b", "c", "d"].map((n) => [`src/${n}.ts`, `import "ext-${n}";\n`])),
  });
  assert.deepEqual(
    importGraph(root, ["src/index.ts"]).external.map((e) => e.source),
    ["ext-a", "ext-b", "ext-c", "ext-d"],
  );
});

test("a workspace package is followed through its exports, and a name it does not export is missing", () => {
  const root = fixtureRoot({
    "packages/contracts/package.json": JSON.stringify({ name: "@finisher/contracts", exports: { "./page": "./src/page/index.ts" } }),
    "packages/contracts/src/page/index.ts": 'import { t } from "@finisher/core-types/tables";\nimport { u } from "@finisher/core-types/unlisted";\nexport const x = [t, u];\n',
    "packages/core-types/package.json": JSON.stringify({ name: "@finisher/core-types", exports: { "./tables": "./src/tables.ts" } }),
    "packages/core-types/src/tables.ts": 'import { Schema } from "effect";\nexport const t = Schema.String;\n',
  });
  const graph = importGraph(root, exportedFiles(root, "packages/contracts/package.json", "./page"));
  assert.deepEqual(graph.external.map(at), ["packages/core-types/src/tables.ts:1 effect"]);
  assert.deepEqual(graph.missing.map(at), ["packages/contracts/src/page/index.ts:2 @finisher/core-types/unlisted"]);
});

test("a directory named by an import is missing: the walk does not take it for a file it has read", () => {
  const root = fixtureRoot({
    "src/page/index.ts": 'export * from "../panel";\n',
    "src/panel/index.ts": 'import { Schema } from "effect";\nexport const p = Schema.String;\n',
  });
  const graph = importGraph(root, ["src/page/index.ts"]);
  assert.deepEqual(graph.missing.map(at), ["src/page/index.ts:1 src/panel"]);
  assert.deepEqual(graph.files, ["src/page/index.ts"]);
});

test("a module named by an expression is reported: the walk cannot say what it loads", () => {
  const root = fixtureRoot({ "src/index.ts": "export const load = (name: string) => import(name);\n" });
  assert.deepEqual(importGraph(root, ["src/index.ts"]).external.map(at), ["src/index.ts:1 <computed>"]);
});

test("every page export is a file of the page entry, and the drift gate and regen hold its generated files", async () => {
  const entries = exportedFiles(ROOT, MANIFEST, "./page");
  assert.deepEqual(
    entries.filter((path) => !path.startsWith("packages/contracts/src/page/")),
    [],
  );
  const { ROWS } = await import("./regen.mjs");
  const row = ROWS.find((r) => r.name === "page contracts");
  assert.ok(row !== undefined, "regen has a page contracts row");
  const generated = importGraph(ROOT, entries).files.filter((path) => path.startsWith("packages/contracts/src/page/generated/"));
  assert.ok(generated.length > 0, "the page entry loads generated files");
  // Every generated file the entry loads is an output of the row: none is written by hand.
  assert.deepEqual(
    generated.filter((path) => !row.outputs.includes(path)),
    [],
  );
  // Nor is any file beside them: one only the compile-time check reads is an output too.
  const dir = "packages/contracts/src/page/generated";
  assert.deepEqual(readdirSync(join(ROOT, dir)).map((name) => `${dir}/${name}`).sort(), [...row.outputs].sort());
  const gate = readFileSync(join(ROOT, "scripts/check-generated-types.mjs"), "utf8");
  for (const path of row.outputs) assert.ok(gate.includes(`"${path}"`), `check-generated-types.mjs holds ${path}`);
});

test("the page measures an inline value with the server's function: the bytes of the indented JSON", async () => {
  const page = await import("../packages/contracts/src/page/index.ts");
  const server = await import("../packages/contracts/src/customise.ts");
  assert.equal(page.inlineValueBytes, server.inlineValueBytes);
  assert.equal(page.inlineValueBytes({ a: "\u00e9" }), Buffer.byteLength('{\n  "a": "\u00e9"\n}'));
});

test("the page asks whose device a person's own is with the server's predicate", async () => {
  const page = await import("../packages/contracts/src/page/index.ts");
  const { isPersonsOwnDevice } = await import("../packages/contracts/src/principal-is.ts");
  assert.equal(page.isPersonsOwnDevice, isPersonsOwnDevice);
  const own = { kind: "device", human: true, subject: "owner" };
  const asked = [own, { ...own, human: false }, { kind: "device", human: true }, { ...own, kind: "console" }];
  assert.deepEqual(asked.map(page.isPersonsOwnDevice), [true, false, false, false]);
});
