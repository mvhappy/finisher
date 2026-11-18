import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const gate = (root) => runGate("./check-module-escapes.mjs", ["--root", root]);
const repo = fileURLToPath(new URL("..", import.meta.url));

const FORBIDDEN = {
  getBuiltinModule: 'const fs = process.getBuiltinModule("node:fs");\n',
  createRequire: 'import { createRequire } from "node:module";\n',
  moduleRequire: 'const fs = module.require("fs");\n',
};

for (const [name, text] of Object.entries(FORBIDDEN)) {
  test(`flags ${name} under apps/finisherd/src`, () => {
    const r = gate(fixtureRoot({ "apps/finisherd/src/agent/claude/x.ts": text }));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /MODULE_ESCAPE apps\/finisherd\/src\/agent\/claude\/x\.ts:1: /);
  });
}

test("flags the CLIs' credential file names in code under apps/finisherd/src (plan 7D Task 19)", () => {
  for (const name of [".credentials.json", "auth.json"]) {
    const r = gate(fixtureRoot({ "apps/finisherd/src/agent/x.ts": `const p = join(home, "${name}");\n` }));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /CREDENTIAL_FILE apps\/finisherd\/src\/agent\/x\.ts:1: /);
  }
  // A comment may name them.
  assert.equal(gate(fixtureRoot({ "apps/finisherd/src/agent/x.ts": "// never opens auth.json\n" })).code, 0);
  // A line marked `GUARD-STAT-ONLY` may (the guard stats them for identity, never opens them; review 7D-5).
  assert.equal(gate(fixtureRoot({ "apps/finisherd/src/agent/x.ts": 'const p = join(home, ".credentials.json"); // GUARD-STAT-ONLY\n' })).code, 0);
  // But the marker does not excuse a module escape on the same line.
  assert.equal(gate(fixtureRoot({ "apps/finisherd/src/agent/x.ts": "createRequire(x); // GUARD-STAT-ONLY auth.json\n" })).code, 1);
});

test("allows comments, tests and other folders", () => {
  const r = gate(
    fixtureRoot({
      "apps/finisherd/src/doc.ts": "// process.getBuiltinModule is not used here\n",
      "apps/finisherd/test/x.test.ts": FORBIDDEN.createRequire,
      "packages/fin-node/native.js": FORBIDDEN.createRequire,
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("the repository passes", () => {
  const r = gate(repo);
  assert.equal(r.code, 0, r.out);
});
