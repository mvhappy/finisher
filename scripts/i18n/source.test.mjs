// The scanners' parser (sp9 plan P1) reads this repository's TypeScript and TSX as it is written.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { walk as files } from "../walk.mjs";
import { isTestFile, parseSource, scopesDeclaring, walk } from "./source.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

test("the parser reads one source file of every package and app, a component where there is one", () => {
  // The first .tsx of each workspace member's src/, else its first .ts: no list to keep.
  const picked = new Map();
  for (const path of files(ROOT)) {
    const at = /^((?:packages|apps)\/[^/]+)\/src\/.+\.(tsx|ts)$/.exec(path);
    if (at === null || path.endsWith(".d.ts") || isTestFile(path)) continue;
    const [, member, ext] = at;
    if (!picked.has(member) || (ext === "tsx" && !picked.get(member).endsWith(".tsx"))) picked.set(member, path);
  }
  assert.ok(picked.size >= 8, `found ${picked.size} members`);
  assert.match(picked.get("packages/ui"), /\.tsx$/);
  for (const path of picked.values()) {
    const ast = parseSource(readFileSync(join(ROOT, path), "utf8"), path);
    assert.ok(ast.program.body.length > 0, path);
  }
});

test("a .ts file's angle-bracket generics are not read as JSX", () => {
  const ast = parseSource("const first = <T,>(xs: T[]): T => xs[0]!;\nconst n = <number>first([1]);\n", "apps/client/src/a.ts");
  assert.equal(ast.program.body.length, 2);
});

test("the walk visits every node once, with the nodes above it", () => {
  const seen = [];
  walk(parseSource('const a = <p title="x">{f(1)}</p>;', "a.tsx"), (node, above) => {
    if (node.type === "NumericLiteral") seen.push(above.map((n) => n.type).slice(-3));
  });
  assert.deepEqual(seen, [["JSXElement", "JSXExpressionContainer", "CallExpression"]]);
});

test("tests, specs, end-to-end runs and declaration files are not product source", () => {
  for (const path of ["apps/client/src/a.test.tsx", "apps/client/e2e/home.spec.ts", "packages/ui/test/support/x.ts", "apps/desktop/tests/a.ts", "packages/ui/src/test-env.d.ts"]) {
    assert.equal(isTestFile(path), true, path);
  }
  assert.equal(isTestFile("apps/client/src/latest/contest.tsx"), false);
});

test("a bare call is to the file's own declaration only under the scope that declares the name, as a value", () => {
  /** For each call `f(...)` of the text, in order: whether a scope over it declares `f`. */
  const own = (text) => {
    const ast = parseSource(text, "a.ts");
    const scopes = scopesDeclaring(ast, "f");
    const out = [];
    walk(ast, (node, above) => {
      if (node.type === "CallExpression" && node.callee.type === "Identifier" && node.callee.name === "f") out.push(above.some((scope) => scopes.has(scope)));
    });
    return out;
  };
  const rows = [
    ['import { f } from "./a"; f(1);', [true], "an import"],
    ['import type { f } from "./a"; f(1);', [false], "an import of a type"],
    ['import { type f } from "./a"; f(1);', [false], "a type among an import's names"],
    ["function f() {} f(1);", [true], "a function of the file"],
    ["f(1); function g() { function f() {} }", [false], "a function declared inside another"],
    ["function g(a, { f }) { f(1); } f(2);", [true, false], "a parameter taken out of an object"],
    ["const g = ([f = h], ...rest) => f(1);", [true], "a parameter with a default, in a list"],
    ["const g = (...f) => f(1); f(2);", [true, false], "a rest parameter"],
    ["try { f(1); } catch (f) { f(2); }", [false, true], "what a catch names"],
    ["{ class f {} f(1); } f(2);", [true, false], "a class in a block"],
    ["const g = function f() { f(1); }; f(2);", [true, false], "a function expression's own name"],
    ["function g() { if (x) { var f = h; } f(1); } f(2);", [true, false], "a var, which is the function's"],
    ["function g() { if (x) { const f = h; } f(1); }", [false], "a const, which is its block's"],
    ["for (const f of fs) f(1); f(2);", [true, false], "a loop's name"],
    ["const { a: { f }, ...others } = o; f(1);", [true], "a name taken out of an object"],
    ["const { a, ...f } = o; f(1);", [true], "the rest of an object"],
    ["const [, f] = o; f(1);", [true], "a name taken out of a list"],
    ["const o = { f() { f(1); } };", [false], "a method of that name declares nothing"],
    ["class A { constructor(private f: F) { f(1); } }", [true], "a parameter that is a property"],
  ];
  for (const [text, expected, what] of rows) assert.deepEqual(own(text), expected, what);
});
