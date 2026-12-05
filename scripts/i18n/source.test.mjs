// The scanners' parser (sp9 plan P1) reads this repository's TypeScript and TSX as it is written.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { walk as files } from "../walk.mjs";
import { isTestFile, parseSource, walk } from "./source.mjs";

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
