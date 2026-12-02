import { test } from "node:test";
import assert from "node:assert/strict";
import { bindingsOf, closeOverImports, compiledIn, existsIn, importsOf, refsInLine, refsOf, scanRefs } from "./land-refs.mjs";
import { fileURLToPath } from "node:url";

const FILES = [
  "resources/linux/apparmor/finisher-sandbox-exec",
  "crates/fin-codecs/tests/data/vp9/vp90-2-02-size-130x132.webm",
  "crates/fin/tests/cli_output_schema.rs",
  "crates/fin/tests/fixtures/x.json",
  "evals/tasks/t1/task.json",
  "packages/core-types/src/generated/index.ts",
  "packages/contracts/limits.json",
  "scripts/check-wasm-deps.mjs",
  "scripts/check-agent-spawn.mjs",
  "scripts/output-conventions.mjs",
  "scripts/output-conventions-allow.json",
  "tests/fixtures/auth/handshake.json",
  "apps/finisherd/src/main.ts",
  "apps/finisherd/test/agent-spawn.test.ts",
];
const exists = existsIn(FILES);
const rs = (line, file = "crates/fin/tests/cli_output_schema.rs", ownerDir = "crates/fin", bindings = {}) => refsInLine(line, { file, ownerDir, exists, bindings });

test("concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../…\"): relative to the crate's root", () => {
  assert.deepEqual(rs('        "/../../resources/linux/apparmor/finisher-sandbox-exec"', "crates/fin-sandbox/tests/namespace_linux.rs", "crates/fin-sandbox"), ["resources/linux/apparmor/finisher-sandbox-exec"]);
  assert.deepEqual(rs('        "/../fin-codecs/tests/data/vp9/vp90-2-02-size-130x132.webm"'), ["crates/fin-codecs/tests/data/vp9/vp90-2-02-size-130x132.webm"]);
  assert.deepEqual(rs('const EVAL_TASKS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals/tasks");', "crates/fin/src/guide_topics_tests.rs"), ["evals/tasks"]);
  assert.deepEqual(rs('        "/../../packages/core-types/src/generated/index.ts"', "crates/fin-media/tests/export_preflight.rs", "crates/fin-media"), ["packages/core-types/src/generated/index.ts"]);
});

test("a binding: `{root}/…` with root = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../…\")", () => {
  const text = 'let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");\nlet core = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages/core-types");\n';
  const b = bindingsOf(text, "crates/fin-core");
  assert.deepEqual(b, { root: "", core: "packages/core-types" });
  assert.deepEqual(rs('let gate = std::fs::read_to_string(format!("{root}/scripts/check-wasm-deps.mjs")).unwrap();', "crates/fin-core/tests/analysis.rs", "crates/fin-core", b), ["scripts/check-wasm-deps.mjs"]);
  assert.deepEqual(rs('let ts = std::fs::read_to_string(format!("{core}/src/generated/index.ts")).unwrap();', "crates/fin-core/tests/asset_update.rs", "crates/fin-core", b), ["packages/core-types/src/generated/index.ts"]);
  assert.deepEqual(rs('format!("{unknown}/scripts/check-wasm-deps.mjs")', "crates/fin-core/tests/analysis.rs", "crates/fin-core", b), []);
});

test("repo-relative and ../ forms; scripts imported by TypeScript tests", () => {
  assert.deepEqual(rs('pub const J: &str = include_str!("../../../packages/contracts/limits.json");', "crates/fin/src/limits.rs"), ["packages/contracts/limits.json"]);
  assert.deepEqual(rs('    .join("../../tests/fixtures/auth/handshake.json");', "crates/fin/src/auth_tests.rs"), ["tests/fixtures/auth/handshake.json"]);
  const ts = (line) => refsInLine(line, { file: "apps/finisherd/test/agent-spawn.test.ts", ownerDir: "apps/finisherd", exists });
  assert.deepEqual(ts('import { check } from "../../../scripts/check-agent-spawn.mjs";'), ["scripts/check-agent-spawn.mjs"]);
  assert.deepEqual(ts('const ALLOW = "scripts/output-conventions-allow.json";'), ["scripts/output-conventions-allow.json"]);
  assert.deepEqual(ts('import x from "../../../scripts/output-conventions.mjs";'), ["scripts/output-conventions.mjs"]);
  assert.deepEqual(rs('"where": "apps/finisherd/src/main.ts:12",'), ["apps/finisherd/src/main.ts"]);
});

test("not references: comments, the crate's own tests/ dir, paths that are not tracked", () => {
  assert.deepEqual(rs("// see packages/contracts/limits.json"), []);
  assert.deepEqual(rs("    /// reads scripts/check-wasm-deps.mjs"), []);
  assert.deepEqual(rs('let p = dir.join("tests/fixtures/x.json");'), [], "crates/fin/tests/fixtures/x.json is fin's own");
  assert.deepEqual(rs('"packages/contracts/missing.json"'), []);
});

test("compiled in: include_str! within the two lines before, outside tests; anything in build.rs", () => {
  const lines = ["let ts = include_str!(concat!(", '    env!("CARGO_MANIFEST_DIR"),', '    "/../../packages/core-types/src/generated/index.ts"', "));"];
  assert.equal(compiledIn("crates/a/src/lib.rs", lines, 2), true);
  assert.equal(compiledIn("crates/a/tests/t.rs", lines, 2), false);
  assert.equal(compiledIn("crates/a/src/x_tests.rs", lines, 2), false);
  assert.equal(compiledIn("crates/a/build.rs", ['let d = "../../third_party/x";'], 0), true);
  assert.equal(compiledIn("crates/a/src/lib.rs", ["", "", "", 'read("../x")'], 3), false);
});

test("refsOf: per owner, no own files, no other owner's whole dir or a top-level dir", () => {
  const owners = [{ kind: "crate", name: "fin", dir: "crates/fin" }, { kind: "crate", name: "fin-core", dir: "crates/fin-core" }, { kind: "package", name: "finisherd", dir: "apps/finisherd" }];
  const sources = [
    { path: "crates/fin/src/limits.rs", text: 'pub const J: &str = include_str!("../../../packages/contracts/limits.json");\nlet c = "crates/fin-core";\nlet r = concat!(env!("CARGO_MANIFEST_DIR"), "/..");\n' },
    { path: "apps/finisherd/test/agent-spawn.test.ts", text: 'import { check } from "../../../scripts/check-agent-spawn.mjs";\n' },
  ];
  const exists2 = existsIn([...FILES, "crates/fin-core/src/lib.rs"]);
  assert.deepEqual(refsOf(sources, owners, exists2), [
    { path: "packages/contracts/limits.json", owner: { kind: "crate", name: "fin" }, propagate: true },
    { path: "scripts/check-agent-spawn.mjs", owner: { kind: "package", name: "finisherd" }, propagate: false },
  ]);
});

test("importsOf: relative imports (static, dynamic, side-effect) that name tracked files", () => {
  const ex = existsIn(["scripts/a.mjs", "scripts/b.mjs", "scripts/lib/c.mjs", "scripts/walk.mjs"]);
  const text = 'import { x } from "./b.mjs";\nimport "./lib/c.mjs";\nconst m = await import("./walk.mjs");\nimport fs from "node:fs";\nimport y from "./gone.mjs";\n';
  assert.deepEqual(importsOf("scripts/a.mjs", text, ex), ["scripts/b.mjs", "scripts/lib/c.mjs", "scripts/walk.mjs"]);
});

test("closeOverImports: a reference to a script brings what it imports, transitively, for the same owner", () => {
  const imports = new Map([["scripts/a.mjs", ["scripts/b.mjs"]], ["scripts/b.mjs", ["scripts/c.mjs", "scripts/a.mjs"]]]);
  const refs = [{ path: "scripts/a.mjs", owner: { kind: "package", name: "p" }, propagate: false }];
  assert.deepEqual(closeOverImports(refs, imports).map((r) => r.path), ["scripts/a.mjs", "scripts/b.mjs", "scripts/c.mjs"]);
});

test("the real tree: scripts imported only indirectly select the tests that reach them", () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const owners = (refs, path) => refs.filter((r) => r.path === path).map((r) => r.owner.name).sort();
  const crates = [];
  const packages = [
    { name: "@finisher/contracts", dir: "packages/contracts" },
    { name: "@finisher/eval", dir: "packages/eval" },
    { name: "finisherd", dir: "apps/finisherd" },
  ];
  const refs = scanRefs(root, crates, packages);
  // contracts' output-conventions test → scripts/output-conventions.mjs → output-conventions-lists.mjs
  assert.ok(owners(refs, "scripts/output-conventions-lists.mjs").includes("@finisher/contracts"));
  // check-agent-spawn.mjs (finisherd's tests) and check-eval-fixtures.mjs (eval's) → walk.mjs
  const walk = owners(refs, "scripts/walk.mjs");
  assert.ok(walk.includes("finisherd") && walk.includes("@finisher/eval"), walk.join(", "));
});
