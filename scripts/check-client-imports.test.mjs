// check-client-imports.mjs: what the client may import. One row a rule, on a fixture tree; the
// last rows hold the gate against the repository and its place in the gates.
import { test } from "node:test";
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { violations } from "./check-client-imports.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const CONTRACTS = JSON.stringify({ name: "@finisher/contracts", exports: { ".": "./src/index.ts", "./errors": "./src/error-catalogue.ts", "./page": "./src/page/index.ts", "./page/panel": "./src/page/panel.ts" } });
const tree = (files) => fixtureRoot({ "packages/contracts/package.json": CONTRACTS, ...files });
/** The gate's findings for a tree (not the closing lines that say what to import instead). */
const findings = (files) => violations(tree(files)).filter((line) => !/^CLIENT_IMPORT_[A-Z]+: /.test(line));
const A = "apps/client/src/a.ts";
/** The findings of one client file, without its path. */
const inFile = (...lines) => findings({ [A]: `${lines.join("\n")}\n` }).map((line) => line.replace(`${A}:`, ""));

test("a tree with no client passes, and so does a client that imports the page entry, its sub-paths and other packages", () => {
  assert.deepEqual(violations(tree({})), []);
  assert.deepEqual(
    findings({
      [A]: 'import { mayCall } from "@finisher/contracts/page";\nimport type { PanelRequest } from "@finisher/contracts/page/panel";\nimport { useState } from "react";\nimport { b } from "./b.ts";\n',
      "apps/client/src/b.ts": "export const b = 1;\n",
      "packages/client-core/src/c.ts": 'export * from "@finisher/contracts/page";\n',
    }),
    [],
  );
});

test("effect is refused by its name, by a sub-path and by its scope", () => {
  assert.deepEqual(inFile('import { Schema } from "effect";', 'import { Rpc } from "effect/rpc";', 'import { NodeRuntime } from "@effect/platform-node";', 'import { x } from "effective";'), [
    '1: CLIENT_IMPORT_EFFECT: "effect" (import)',
    '2: CLIENT_IMPORT_EFFECT: "effect/rpc" (import)',
    '3: CLIENT_IMPORT_EFFECT: "@effect/platform-node" (import)',
  ]);
});

test("the contracts barrel is refused", () => {
  assert.deepEqual(inFile('import { FinRpcs } from "@finisher/contracts";'), ['1: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts" (import)']);
});

test("a contracts path that is not a page export is refused: another export, a file under the page entry, a source path", () => {
  assert.deepEqual(inFile('import { classOf } from "@finisher/contracts/errors";', 'import { RPC_RULES } from "@finisher/contracts/page/generated/rules.ts";', 'import { x } from "@finisher/contracts/src/page/index.ts";'), [
    '1: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts/errors" (import)',
    '2: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts/page/generated/rules.ts" (import)',
    '3: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts/src/page/index.ts" (import)',
  ]);
});

test("the page exports are read from the contracts' package.json, not from a list in the gate", () => {
  const file = { [A]: 'import { x } from "@finisher/contracts/page/panel";\n' };
  assert.deepEqual(findings(file), []);
  const without = JSON.stringify({ name: "@finisher/contracts", exports: { "./page": "./src/page/index.ts" } });
  assert.deepEqual(findings({ ...file, "packages/contracts/package.json": without }), [`${A}:1: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts/page/panel" (import)`]);
});

test("every way of naming a module is read: a type import, a re-export, a dynamic import, require and a bare import", () => {
  assert.deepEqual(
    inFile(
      'import type { Schema } from "effect";',
      'import { type Effect } from "effect";',
      'export { Schema } from "effect";',
      'export * from "effect/Schema";',
      'export type { Rpc } from "effect/rpc";',
      'const lazy = () => import("effect");',
      'const old = require("effect");',
      'import "effect";',
      'let t: import("effect").Effect.Effect<void>;',
      "const tpl = await import(`effect`);",
    ),
    [
      '1: CLIENT_IMPORT_EFFECT: "effect" (import type)',
      '2: CLIENT_IMPORT_EFFECT: "effect" (import)',
      '3: CLIENT_IMPORT_EFFECT: "effect" (export from)',
      '4: CLIENT_IMPORT_EFFECT: "effect/Schema" (export from)',
      '5: CLIENT_IMPORT_EFFECT: "effect/rpc" (export type from)',
      '6: CLIENT_IMPORT_EFFECT: "effect" (import())',
      '7: CLIENT_IMPORT_EFFECT: "effect" (require)',
      '8: CLIENT_IMPORT_EFFECT: "effect" (import)',
      '9: CLIENT_IMPORT_EFFECT: "effect" (import type)',
      '10: CLIENT_IMPORT_EFFECT: "effect" (import())',
    ],
  );
});

test("createRequire is read as a require: called at once, and through a name of the same file", () => {
  assert.deepEqual(
    inFile(
      'import { createRequire } from "node:module";',
      'const direct = createRequire(import.meta.url)("effect");',
      "const req = createRequire(import.meta.url);",
      'const early = () => late("@finisher/contracts");',
      'const named = req("effect/Schema");',
      "let late;",
      "late = module.createRequire(import.meta.url);",
      "const computed = (name) => req(name);",
      'const other = notRequire("effect");',
    ),
    ['2: CLIENT_IMPORT_EFFECT: "effect" (require)', '4: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts" (require)', '5: CLIENT_IMPORT_EFFECT: "effect/Schema" (require)', "8: CLIENT_IMPORT_COMPUTED: a module named by an expression (require)"],
  );
});

test("a test double's real module is read too", () => {
  assert.deepEqual(inFile('const real = await vi.importActual("@finisher/contracts");'), ['1: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts" (importActual)']);
});

test("test files, component files and both client roots are read", () => {
  const bad = 'import { Schema } from "effect";\n';
  assert.deepEqual(
    findings({
      "apps/client/src/a.test.ts": bad,
      "apps/client/src/view.tsx": `${bad}export const V = () => <p />;\n`,
      "apps/client/e2e/run.spec.ts": bad,
      "apps/client/vite.config.ts": bad,
      "packages/client-core/src/store.ts": bad,
      "packages/client-core/test/support/build.ts": bad,
      "packages/preview/src/free.ts": bad,
      "apps/finisherd/src/free.ts": bad,
    }),
    ["apps/client/e2e/run.spec.ts", "apps/client/src/a.test.ts", "apps/client/src/view.tsx", "apps/client/vite.config.ts", "packages/client-core/src/store.ts", "packages/client-core/test/support/build.ts"].map(
      (path) => `${path}:1: CLIENT_IMPORT_EFFECT: "effect" (import)`,
    ),
  );
});

test("a relative path out of the package is refused: it is a way around the names", () => {
  assert.deepEqual(
    findings({
      "apps/client/src/deep/a.ts": 'import { ok } from "../b.ts";\nimport { FinRpcs } from "../../../../packages/contracts/src/index.ts";\nimport { y } from "/abs/effect.ts";\n',
      "packages/client-core/src/c.ts": 'import { a } from "../../../apps/client/src/a.ts";\n',
    }),
    [
      'apps/client/src/deep/a.ts:2: CLIENT_IMPORT_ESCAPES: "../../../../packages/contracts/src/index.ts" (import)',
      'apps/client/src/deep/a.ts:3: CLIENT_IMPORT_ESCAPES: "/abs/effect.ts" (import)',
      'packages/client-core/src/c.ts:1: CLIENT_IMPORT_ESCAPES: "../../../apps/client/src/a.ts" (import)',
    ],
  );
});

test("a file: URL is a path; a scheme that names no file of the repository is not", () => {
  assert.deepEqual(inFile('import { x } from "file:///abs/effect.ts";', 'import { readFileSync } from "node:fs";', 'import routes from "virtual:routes";', 'import pixel from "data:text/javascript,export default 1";'), [
    '1: CLIENT_IMPORT_ESCAPES: "file:///abs/effect.ts" (import)',
  ]);
});

test("a bundler's query after a name does not hide the module it names", () => {
  assert.deepEqual(inFile('import Worker from "effect?worker";', 'import text from "@finisher/contracts?raw";', 'import url from "@finisher/contracts/page?url";', 'import W from "./w.ts?worker";', 'import far from "../../../packages/contracts/src/index.ts?raw";'), [
    '1: CLIENT_IMPORT_EFFECT: "effect?worker" (import)',
    '2: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts?raw" (import)',
    '5: CLIENT_IMPORT_ESCAPES: "../../../packages/contracts/src/index.ts?raw" (import)',
  ]);
});

test("a bundler's glob is read as the modules it loads: each pattern, but not one that only excludes", () => {
  assert.deepEqual(
    inFile(
      'const far = import.meta.glob("../../../packages/contracts/src/*.ts");',
      'const some = import.meta.glob(["./messages/*.json", "!./messages/draft.json", "/src/**/*.ts"], { eager: true });',
      "const any = (pattern) => import.meta.glob(pattern);",
    ),
    [
      '1: CLIENT_IMPORT_ESCAPES: "../../../packages/contracts/src/*.ts" (import.meta.glob)',
      '2: CLIENT_IMPORT_ESCAPES: "/src/**/*.ts" (import.meta.glob)',
      "3: CLIENT_IMPORT_COMPUTED: a module named by an expression (import.meta.glob)",
    ],
  );
});

test("a URL made from the module's own is read as the file a bundler loads there; any other URL is not", () => {
  assert.deepEqual(
    inFile(
      'const far = new Worker(new URL("../../../packages/contracts/src/index.ts", import.meta.url));',
      'const near = new Worker(new URL("./worker.ts", import.meta.url));',
      "const icon = (name) => new URL(`./icons/${name}.svg`, import.meta.url);",
      'const site = new URL("../../../docs", "https://example.com/a/b/c/");',
      "const page = new URL(location.href);",
    ),
    ['1: CLIENT_IMPORT_ESCAPES: "../../../packages/contracts/src/index.ts" (new URL)'],
  );
});

test("a module named by a computed text is refused unless its fixed start keeps it inside the package", () => {
  assert.deepEqual(
    inFile(
      "const one = (locale) => import(`./messages/${locale}.json`);",
      'const two = (name) => import("../assets/" + name);',
      "const three = (name) => import(name);",
      "const four = (name) => import(`@finisher/${name}`);",
      "const five = (name) => require(`../../../${name}`);",
    ),
    ["3: CLIENT_IMPORT_COMPUTED: a module named by an expression (import())", "4: CLIENT_IMPORT_COMPUTED: a module named by an expression (import())", "5: CLIENT_IMPORT_COMPUTED: a module named by an expression (require)"],
  );
});

test("a computed text that starts inside the package and then climbs out is refused: a later fixed part holds `..`", () => {
  assert.deepEqual(
    inFile(
      'const one = () => import("./" + "../../../packages/contracts/src/index.ts");',
      'const two = () => import(`./${".."}/../../packages/contracts/src/index.ts`);',
      "const three = (name) => import(`./messages/${name}/../../../../packages/contracts/src/index.ts`);",
      'const four = (name) => require("./a/" + name + "/..");',
      // The start may climb where that stays inside the package, and a later part may hold dots that climb nowhere.
      "const five = (name) => import(`../assets/${name}.v2.json`);",
    ),
    [1, 2, 3].map((line) => `${line}: CLIENT_IMPORT_COMPUTED: a module named by an expression (import())`).concat("4: CLIENT_IMPORT_COMPUTED: a module named by an expression (require)"),
  );
});

test("a file that does not parse is a finding, not a pass", () => {
  const found = inFile("import { Schema } from 'effect';", "const broken = ;");
  assert.equal(found.length, 1);
  assert.match(found[0], /^2: CLIENT_IMPORT_PARSE: /);
});

test("a failing gate says once per rule what to import instead, naming the page exports", () => {
  const lines = violations(tree({ [A]: 'import { Schema } from "effect";\nimport { FinRpcs } from "@finisher/contracts";\n' }));
  assert.deepEqual(lines.slice(0, 2), [`${A}:1: CLIENT_IMPORT_EFFECT: "effect" (import)`, `${A}:2: CLIENT_IMPORT_CONTRACTS: "@finisher/contracts" (import)`]);
  const instead = lines.slice(2);
  assert.equal(instead.length, 2);
  assert.match(instead[0], /^CLIENT_IMPORT_EFFECT: .*@finisher\/contracts\/page/);
  assert.match(instead[1], /^CLIENT_IMPORT_CONTRACTS: .*@finisher\/contracts\/page, @finisher\/contracts\/page\/panel/);
});

test("the repository passes, and the gate runs with the fast ones", async () => {
  assert.deepEqual(violations(ROOT), []);
  const { steps, selectSteps } = await import("./gates.mjs");
  const fast = selectSteps(steps, { fast: true }).map(([, args]) => args[0]);
  assert.ok(fast.includes("scripts/check-client-imports.mjs"));
});
