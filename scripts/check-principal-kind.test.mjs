import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const gate = (root) => runGate("./check-principal-kind.mjs", ["--root", root]);
const repo = fileURLToPath(new URL("..", import.meta.url));
const SRC = "apps/finisherd/src/x.ts";

// One fixture per form the gate catches (arch D53, #309), each on line 2.
const FORMS = {
  "literal equality": 'const a = 1;\nif (p.kind === "device") ok();\n',
  "literal equality, reversed": 'const a = 1;\nif ("agent" !== principal.kind) ok();\n',
  "switch dispatch": 'const a = 1;\nswitch (p.kind) {\n  case "console":\n    break;\n}\n',
  "set membership": "const a = 1;\nif (SET.has(principal.kind)) ok();\n",
  "list membership": "const a = 1;\nif (LIST.includes(p.kind)) ok();\n",
  "inline list membership": 'const a = 1;\nif (["agent", "mcp"].includes(x.kind)) ok();\n',
  "identity pair": "const a = 1;\nif (a.kind !== b.kind || a.id !== b.id) ok();\n",
  "identity pair, principal named": "const a = 1;\nif (live.kind !== rights.principal.kind) ok();\n",
  "loose equality": 'const a = 1;\nif (p.kind != "mcp") ok();\n',
  "destructured kind": 'const { kind, id } = principal;\nif (kind !== "agent" && kind !== "mcp") ok();\n',
  "destructured kind, renamed": 'const { id, kind: k } = self;\nif ("device" === k) ok();\n',
};

for (const [name, text] of Object.entries(FORMS)) {
  test(`flags ${name} with file and line`, () => {
    const r = gate(fixtureRoot({ [SRC]: text }));
    assert.equal(r.code, 1, r.out);
    assert.match(r.out, /PRINCIPAL_KIND apps\/finisherd\/src\/x\.ts:2: /);
  });
}

test("flags the forms in contracts too", () => {
  const r = gate(fixtureRoot({ "packages/contracts/src/x.ts": FORMS["literal equality"] }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /PRINCIPAL_KIND packages\/contracts\/src\/x\.ts:2: /);
});

test("allows the forms inside principal-is.ts, tests, comments and other folders", () => {
  const files = {};
  for (const [i, text] of Object.values(FORMS).entries()) {
    files[`apps/finisherd/test/x${i}.test.ts`] = text;
    files[`apps/finisherd/src/y${i}.test.ts`] = text;
    files[`apps/desktop/src/y${i}.ts`] = text;
  }
  files["packages/contracts/src/principal-is.ts"] = Object.values(FORMS).join("");
  files["apps/finisherd/src/doc.ts"] = '// p.kind === "device" is asked through isDevice\n * SET.has(p.kind)\n';
  const r = gate(fixtureRoot(files));
  assert.equal(r.code, 0, r.out);
});

test("allows a marked classifier: on its switch, or on the line above a switch or an if", () => {
  const r = gate(
    fixtureRoot({
      "apps/finisherd/src/a.ts": 'switch (p.kind) { // kind-classifier: principal kind → source\n  case "console":\n    break;\n}\n',
      "apps/finisherd/src/b.ts": '  // kind-classifier: principal kind → source\n  switch (p.kind) {\n    case "console":\n      break;\n  }\n',
      "apps/finisherd/src/c.ts": "  // kind-classifier: job owner → class\n  if (PERSON_KINDS.has(owner.kind)) return 1;\n",
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("a classifier marker covers only the next line", () => {
  const r = gate(fixtureRoot({ [SRC]: '// kind-classifier: x\nconst a = 1;\nif (p.kind === "device") ok();\n' }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /x\.ts:3: /);
});

test("allows a line ending in a kind-check reason (another union sharing a member name)", () => {
  const r = gate(fixtureRoot({ [SRC]: 'if (c.kind !== "agent") continue; // kind-check: a credential row\n' }));
  assert.equal(r.code, 0, r.out);
  // An empty reason does not count.
  assert.equal(gate(fixtureRoot({ [SRC]: 'if (c.kind !== "agent") continue; // kind-check:\n' })).code, 1);
});

test("leaves other unions alone: no principal-kind case, other members, other names", () => {
  const r = gate(
    fixtureRoot({
      [SRC]: [
        'switch (e.kind) {\n  case "started":\n    break;\n}',
        'if (owner.kind === "system") ok();',
        "if (HISTORY_KINDS.has(n.kind)) ok();",
        "if (row.kind !== ref.kind) ok();",
        'if (kind === "agent") ok();',
        "const { kind } = ref;",
        'if (kind === "agent") ok();',
      ].join("\n"),
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("the sites once deferred for #309 are flagged at their own paths too (#613)", () => {
  const line = '      const restricted = p === undefined || p.kind === "device" || p.projects !== "*";\n';
  assert.equal(gate(fixtureRoot({ "apps/finisherd/src/chain/resolve.ts": line })).code, 1);
  assert.equal(gate(fixtureRoot({ [SRC]: line })).code, 1);
});

test("flags a principal's human read alone (#579), with file and line", () => {
  for (const line of ["if (!p.human) refuse();", "const ok = by.human && x;", "if (rights.principal.human) ok();", "return invoker?.human === true;", "if (!principalOf(options).human) refuse();", "const { human, id } = principal;"]) {
    const r = gate(fixtureRoot({ [SRC]: `const a = 1;\n${line}\n` }));
    assert.equal(r.code, 1, line);
    assert.match(r.out, /PRINCIPAL_HUMAN apps\/finisherd\/src\/x\.ts:2: /, line);
  }
});

test("allows a human copy into a field, other objects, and a person-check reason on the line or above", () => {
  const r = gate(
    fixtureRoot({
      [SRC]: [
        "const a = { human: p.human, kind: p.kind };",
        "if (row.human) ok();",
        "if (row.ok) ok(); // p.human is asked through personPresent",
        "const { kind, id } = principal;",
        "if (!p.human) refuse(); // person-check: a display rule",
        "// person-check: behind the chain's human-only rule",
        "if (!by.human) refuse();",
      ].join("\n"),
    }),
  );
  assert.equal(r.code, 0, r.out);
  // An empty reason does not count, and a marker covers only the next line.
  assert.equal(gate(fixtureRoot({ [SRC]: "if (!p.human) refuse(); // person-check:\n" })).code, 1);
  assert.equal(gate(fixtureRoot({ [SRC]: "// person-check: x\nconst a = 1;\nif (!p.human) refuse();\n" })).code, 1);
});

test("the repository passes", () => {
  const r = gate(repo);
  assert.equal(r.code, 0, r.out);
});
